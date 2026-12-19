import 'dart:io';

import 'package:file_selector/file_selector.dart' as fs;
import 'package:material_ui/material_ui.dart';
import 'package:mobile_scanner/mobile_scanner.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// Read a pairing code from an image file (a screenshot or photo of the
/// QR). Null if the image holds no QR code. Android only.
Future<String?> codeFromImage(String path) async {
  final controller = MobileScannerController(autoStart: false);
  try {
    final found = await controller.analyzeImage(path);
    for (final b in found?.barcodes ?? const <Barcode>[]) {
      final v = b.rawValue;
      if (v != null && v.startsWith('syncmax:')) return v;
    }
    return null;
  } finally {
    await controller.dispose();
  }
}

/// Use a code another device shows: scan it with the camera, read it from
/// an image, or paste it. Then pick where to keep the folder it shares.
class PairJoinPage extends StatefulWidget {
  const PairJoinPage({super.key, required this.c, this.android});

  final AppController c;

  /// Show the camera and image scanners; null means "on Android". Tests
  /// set it to draw the phone page on a PC.
  @visibleForTesting
  final bool? android;

  @override
  State<PairJoinPage> createState() => _PairJoinPageState();
}

class _PairJoinPageState extends State<PairJoinPage> {
  final _paste = TextEditingController();
  bool _busy = false;
  bool _camera = false;
  String? _message;

  /// Where a shared folder goes on a PC (D26), and the folder the user
  /// chose instead, if any. Both null on a phone: its picker asks.
  DefaultParent? _parent;
  String? _location;

  @override
  void initState() {
    super.initState();
    _loadParent();
  }

  Future<void> _loadParent() async {
    try {
      final p = await widget.c.host.defaultParent();
      if (mounted) setState(() => _parent = p);
    } catch (e) {
      // No default: the where row asks the user to choose a folder.
      if (mounted) setState(() => _message = errorText(e));
    }
  }

  Future<void> _chooseLocation() async {
    try {
      final where = await widget.c.host.pickFolder();
      if (where != null && mounted) setState(() => _location = where);
    } catch (e) {
      if (mounted) setState(() => _message = errorText(e));
    }
  }

  Future<void> _use(String code) async {
    if (_busy) return;
    setState(() {
      _busy = true;
      _camera = false;
      _message = 'Pairing...';
    });
    try {
      final r = await joinWithCode(widget.c, code.trim(), location: _location);
      setState(
        () => _message = r == null
            ? 'Cancelled'
            : 'Paired with ${r.peerName}. ${r.folderName} now syncs.',
      );
    } catch (e) {
      setState(() => _message = 'Pairing failed: $e');
    } finally {
      setState(() => _busy = false);
    }
  }

  Future<void> _fromImage() async {
    final file = await fs.openFile(
      acceptedTypeGroups: const [
        fs.XTypeGroup(label: 'images', extensions: ['png', 'jpg', 'jpeg']),
      ],
    );
    if (file == null) return;
    final code = await codeFromImage(file.path);
    if (code == null) {
      setState(() => _message = 'No Syncmax code in that image');
      return;
    }
    await _use(code);
  }

  @override
  Widget build(BuildContext context) {
    final android = widget.android ?? Platform.isAndroid;
    final text = Theme.of(context).textTheme;
    final c = MaxColors.of(context);
    return Scaffold(
      appBar: ColumnAppBar(title: const Text('Join with a code')),
      body: PageList(
        children: [
          Text(
            'On the PC, open Syncmax and choose "Pair a phone". Then scan '
            'the code it shows.',
            style: text.bodyMedium!.copyWith(color: c.inkSoft),
          ),
          const SizedBox(height: Space.l),
          if (android && _camera) ...[
            ClipRRect(
              borderRadius: BorderRadius.circular(Radii.card),
              child: SizedBox(
                height: 320,
                child: MobileScanner(
                  onDetect: (capture) {
                    for (final b in capture.barcodes) {
                      final v = b.rawValue;
                      if (v != null && v.startsWith('syncmax:')) {
                        _use(v);
                        return;
                      }
                    }
                  },
                ),
              ),
            ),
            const SizedBox(height: Space.m),
          ],
          if (android)
            Wrap(
              spacing: Space.s,
              runSpacing: Space.s,
              children: [
                FilledButton.icon(
                  key: const Key('scan-camera'),
                  icon: const LineIcon(LinePaths.scan),
                  label: Text(
                    _camera ? 'Stop the camera' : 'Scan with the camera',
                  ),
                  onPressed: _busy
                      ? null
                      : () => setState(() => _camera = !_camera),
                ),
                OutlinedButton.icon(
                  key: const Key('scan-image'),
                  icon: const LineIcon(LinePaths.image),
                  label: const Text('Scan an image'),
                  onPressed: _busy ? null : _fromImage,
                ),
              ],
            ),
          const SizedBox(height: Space.xl),
          if (!android) ...[
            _Where(
              parent: _parent,
              chosen: _location,
              onChoose: _busy ? null : _chooseLocation,
            ),
            const SizedBox(height: Space.xl),
          ],
          TextField(
            key: const Key('paste-code'),
            controller: _paste,
            decoration: const InputDecoration(
              labelText: 'Or paste the code',
              hintText: 'syncmax:...',
            ),
          ),
          const SizedBox(height: Space.m),
          Align(
            alignment: Alignment.centerLeft,
            child: android
                ? OutlinedButton(
                    key: const Key('use-code'),
                    onPressed: _busy ? null : () => _use(_paste.text),
                    child: const Text('Use this code'),
                  )
                : FilledButton(
                    key: const Key('use-code'),
                    onPressed: _busy ? null : () => _use(_paste.text),
                    child: const Text('Use this code'),
                  ),
          ),
          if (_message != null) ...[
            const SizedBox(height: Space.l),
            Note(
              danger:
                  _message!.startsWith('Pairing failed') ||
                  _message!.startsWith('No Syncmax code'),
              child: Text(_message!, key: const Key('join-result')),
            ),
          ],
        ],
      ),
    );
  }
}

/// Where a folder shared by the code goes on a PC, and the button to put
/// it somewhere else.
class _Where extends StatelessWidget {
  const _Where({required this.parent, required this.chosen, this.onChoose});

  final DefaultParent? parent;
  final String? chosen;
  final VoidCallback? onChoose;

  @override
  Widget build(BuildContext context) {
    final text = Theme.of(context).textTheme;
    final note = chosen == null ? parent?.note : null;
    return Column(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Text('Where a shared folder goes', style: text.titleSmall),
        const SizedBox(height: Space.s),
        Text(
          switch ((chosen, parent)) {
            (final String c, _) => 'In $c',
            (null, final DefaultParent p) =>
              'In ${p.path}, in a new folder with its name',
            (null, null) => 'Choose a folder for it first',
          },
          key: const Key('join-where'),
          style: text.bodyMedium,
        ),
        if (note != null) ...[
          const SizedBox(height: Space.m),
          Note(icon: LinePaths.info, child: Text(note)),
        ],
        const SizedBox(height: Space.m),
        OutlinedButton(
          key: const Key('join-choose-folder'),
          onPressed: onChoose,
          child: const Text('Choose another folder'),
        ),
      ],
    );
  }
}

/// Pair with `code`. A code that shares a folder keeps it at `location` if
/// given; else on a desktop in a new folder under the default parent, named
/// after it (D26); else (a phone) where the user picks. A code that asks
/// for a folder gets this device's only folder. Null if the user cancelled
/// the picker.
Future<PairResult?> joinWithCode(
  AppController c,
  String code, {
  String? location,
}) => joinWith(
  c,
  code,
  gives: codeGives(code: code),
  location: location,
);

/// [joinWithCode] once the code's kind is known; tests call it directly.
@visibleForTesting
Future<PairResult?> joinWith(
  AppController c,
  String code, {
  required bool gives,
  String? location,
}) async {
  final PairResult r;
  if (gives) {
    final parent = location == null ? await c.host.defaultParent() : null;
    if (parent != null) {
      r = await c.app.pairJoinTakeInto(code: code, parent: parent.path);
    } else {
      final where = location ?? await c.host.pickFolder();
      if (where == null) return null;
      r = await c.app.pairJoinTake(code: code, location: where);
    }
  } else {
    r = await c.app.pairJoinGive(code: code);
  }
  await c.refresh();
  return r;
}
