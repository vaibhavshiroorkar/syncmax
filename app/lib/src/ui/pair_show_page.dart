import 'package:material_ui/material_ui.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../controller.dart';
import '../rust/api/app.dart';

/// How long a shown code waits for the phone.
const pairWaitSecs = 300;

/// The PC shares a folder: it shows a QR code and waits for a phone to
/// scan it. The code works once.
class PairShowPage extends StatefulWidget {
  const PairShowPage({super.key, required this.c});

  final AppController c;

  @override
  State<PairShowPage> createState() => _PairShowPageState();
}

class _PairShowPageState extends State<PairShowPage> {
  String? folder;
  String? code;
  String? result;
  String? error;

  @override
  void initState() {
    super.initState();
    final names = widget.c.folders.map((f) => f.name).toList();
    folder = names.isNotEmpty ? names.first : null;
  }

  Future<void> _show() async {
    setState(() {
      code = null;
      result = null;
      error = null;
    });
    try {
      final text = await widget.c.app.pairShowGive(folder: folder);
      setState(() => code = text);
      final PairResult r = await widget.c.app.pairWait(timeoutSecs: pairWaitSecs);
      await widget.c.refresh();
      setState(() {
        code = null;
        result = 'Paired with ${r.peerName}. ${r.folderName} now syncs.';
      });
    } catch (e) {
      setState(() {
        code = null;
        error = '$e';
      });
    }
  }

  @override
  void dispose() {
    if (code != null) widget.c.app.pairCancel();
    super.dispose();
  }

  @override
  Widget build(BuildContext context) {
    final names = widget.c.folders.map((f) => f.name).toList();
    return Scaffold(
      appBar: AppBar(title: const Text('Pair a phone')),
      body: Center(
        child: SingleChildScrollView(
          padding: const EdgeInsets.all(16),
          child: Column(
            mainAxisSize: MainAxisSize.min,
            children: [
              const Text(
                '1. Install Syncmax on the phone.\n'
                '2. In Syncmax on the phone, tap "Join a PC folder".\n'
                '3. Scan this code. The phone and this PC must be on the '
                'same network.',
              ),
              const SizedBox(height: 12),
              if (names.length > 1)
                DropdownButton<String>(
                  value: folder,
                  items: [
                    for (final n in names)
                      DropdownMenuItem(value: n, child: Text('Share $n')),
                  ],
                  onChanged: code == null
                      ? (v) => setState(() => folder = v)
                      : null,
                ),
              if (code != null) ...[
                Semantics(
                  label: 'Pairing QR code',
                  // A boundary so tests can save the QR exactly as shown.
                  child: RepaintBoundary(
                    key: const Key('pair-qr-image'),
                    child: Container(
                      color: Colors.white,
                      padding: const EdgeInsets.all(12),
                      child: QrImageView(
                        key: const Key('pair-qr'),
                        data: code!,
                        size: 280,
                      ),
                    ),
                  ),
                ),
                const SizedBox(height: 8),
                SelectableText(code!, key: const Key('pair-code')),
                const SizedBox(height: 8),
                const Text('Waiting for the phone...'),
              ] else
                FilledButton(
                  key: const Key('show-code'),
                  onPressed: folder == null ? null : _show,
                  child: Text(result == null ? 'Show the code' : 'Pair another'),
                ),
              if (result != null)
                Padding(
                  padding: const EdgeInsets.all(12),
                  child: Text(result!, key: const Key('pair-result')),
                ),
              if (error != null)
                Padding(
                  padding: const EdgeInsets.all(12),
                  child: Text('Pairing failed: $error'),
                ),
            ],
          ),
        ),
      ),
    );
  }
}
