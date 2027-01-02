import 'package:material_ui/material_ui.dart';
import 'package:qr_flutter/qr_flutter.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'received_folder_place.dart';
import 'theme.dart';

/// How long a shown code waits for the phone.
const pairWaitSecs = 300;

/// The PC shows a QR code and waits for a phone to scan it. One of the two
/// shares a folder, and the other gets it. The code works once.
class PairShowPage extends StatefulWidget {
  const PairShowPage({super.key, required this.c});

  final AppController c;

  @override
  State<PairShowPage> createState() => _PairShowPageState();
}

class _PairShowPageState extends State<PairShowPage> {
  /// The phone shares a folder of its own and this PC gets it, not the
  /// other way round.
  late bool gets = widget.c.folders.isEmpty;

  /// Where a folder from the phone goes: in a new folder here (D26), or in
  /// the one the user chose.
  DefaultParent? _parent;
  String? _location;

  String? folder;
  String? code;
  String? result;
  String? error;

  @override
  void initState() {
    super.initState();
    final names = widget.c.folders.map((f) => f.name).toList();
    folder = names.isNotEmpty ? names.first : null;
    _loadParent();
  }

  Future<void> _loadParent() async {
    try {
      final p = await widget.c.host.defaultParent();
      if (mounted) setState(() => _parent = p);
    } catch (e) {
      // No default: the page asks for a folder.
      if (mounted) setState(() => error = errorText(e));
    }
  }

  Future<void> _chooseLocation() async {
    try {
      final where = await widget.c.host.pickFolder();
      if (where != null && mounted) setState(() => _location = where);
    } catch (e) {
      if (mounted) setState(() => error = errorText(e));
    }
  }

  bool get _ready =>
      gets ? _location != null || _parent != null : folder != null;

  Future<String> _newCode() {
    final app = widget.c.app;
    if (!gets) return app.pairShowGive(folder: folder);
    final location = _location;
    return location != null
        ? app.pairShowTake(location: location)
        : app.pairShowTakeInto(parent: _parent!.path);
  }

  Future<void> _show() async {
    setState(() {
      code = null;
      result = null;
      error = null;
    });
    try {
      final text = await _newCode();
      if (!mounted) {
        // Left before the code was there: nobody will see it.
        widget.c.app.pairCancel();
        return;
      }
      setState(() => code = text);
      final PairResult r = await widget.c.app.pairWait(
        timeoutSecs: pairWaitSecs,
      );
      await widget.c.refresh();
      if (!mounted) return;
      setState(() {
        code = null;
        result = 'Paired with ${r.peerName}. ${r.folderName} now syncs.';
      });
    } catch (e) {
      // Leaving the page ends the wait too.
      if (!mounted) return;
      setState(() {
        code = null;
        error = errorText(e);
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
    final text = Theme.of(context).textTheme;
    final c = MaxColors.of(context);
    return Scaffold(
      appBar: ColumnAppBar(title: const Text('Pair a phone')),
      body: PageList(
        children: [
          ChoiceTrack<bool>(
            value: gets,
            options: const [
              Choice(false, 'Share a PC folder', key: Key('pair-gives')),
              Choice(true, 'Get a phone folder', key: Key('pair-gets')),
            ],
            onChanged: code != null
                ? null
                : (v) => setState(() {
                    gets = v;
                    result = null;
                    error = null;
                  }),
          ),
          const SizedBox(height: Space.xl),
          const _Step(n: 1, text: 'Install Syncmax on the phone.'),
          const _Step(
            n: 2,
            text: 'In Syncmax on the phone, tap "Pair with a PC".',
          ),
          _Step(
            n: 3,
            text: gets
                ? 'Scan this code, then choose the phone folder to share. '
                      'The phone and this PC must be on the same network.'
                : 'Scan this code. The phone and this PC must be on the '
                      'same network.',
          ),
          const SizedBox(height: Space.l),
          if (gets) ...[
            ReceivedFolderPlace(
              title: 'Where the phone folder goes',
              parent: _parent,
              chosen: _location,
              onChoose: code == null ? _chooseLocation : null,
            ),
            const SizedBox(height: Space.l),
          ] else if (names.isEmpty) ...[
            const EmptyHint('No folder syncs on this PC yet. Add one first.'),
            const SizedBox(height: Space.l),
          ] else if (names.length > 1) ...[
            _FolderPicker(
              value: folder,
              names: names,
              onChanged: code == null
                  ? (v) => setState(() => folder = v)
                  : null,
            ),
            const SizedBox(height: Space.l),
          ],
          if (code != null) ...[
            Center(
              child: Container(
                // A scanner needs dark on light in both looks.
                decoration: BoxDecoration(
                  color: MaxColors.qrPaper,
                  borderRadius: BorderRadius.circular(Radii.card),
                  border: Border.all(color: c.line),
                ),
                padding: const EdgeInsets.all(Space.xs),
                child: Semantics(
                  label: 'Pairing QR code',
                  // A boundary so tests can save the QR exactly as shown:
                  // an opaque white square, without the rounded frame.
                  child: RepaintBoundary(
                    key: const Key('pair-qr-image'),
                    child: Container(
                      color: MaxColors.qrPaper,
                      padding: const EdgeInsets.all(Space.m),
                      child: QrImageView(
                        key: const Key('pair-qr'),
                        data: code!,
                        size: 280,
                      ),
                    ),
                  ),
                ),
              ),
            ),
            const SizedBox(height: Space.m),
            Center(
              child: SelectableText(
                code!,
                key: const Key('pair-code'),
                textAlign: TextAlign.center,
                style: text.labelSmall,
              ),
            ),
            const SizedBox(height: Space.l),
            Row(
              mainAxisAlignment: MainAxisAlignment.center,
              children: [
                const SizedBox.square(
                  dimension: 16,
                  child: CircularProgressIndicator(strokeWidth: 2),
                ),
                const SizedBox(width: Space.m),
                Text('Waiting for the phone...', style: text.bodyMedium),
              ],
            ),
          ] else
            Align(
              alignment: Alignment.centerLeft,
              child: FilledButton.icon(
                key: const Key('show-code'),
                icon: const LineIcon(LinePaths.qr),
                onPressed: _ready ? _show : null,
                label: Text(result == null ? 'Show the code' : 'Pair another'),
              ),
            ),
          if (result != null) ...[
            const SizedBox(height: Space.l),
            Note(
              icon: LinePaths.done,
              child: Text(result!, key: const Key('pair-result')),
            ),
          ],
          if (error != null) ...[
            const SizedBox(height: Space.l),
            Note(danger: true, child: Text('Pairing failed: $error')),
          ],
        ],
      ),
    );
  }
}

/// One numbered step of the pairing how-to.
class _Step extends StatelessWidget {
  const _Step({required this.n, required this.text});

  final int n;
  final String text;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    final style = Theme.of(context).textTheme;
    return Padding(
      padding: const EdgeInsets.only(bottom: Space.m),
      child: Row(
        crossAxisAlignment: CrossAxisAlignment.start,
        children: [
          Container(
            width: 24,
            height: 24,
            alignment: Alignment.center,
            decoration: BoxDecoration(color: c.fill, shape: BoxShape.circle),
            child: Text('$n', style: style.labelMedium),
          ),
          const SizedBox(width: Space.m),
          Expanded(
            child: Padding(
              padding: const EdgeInsets.only(top: 2),
              child: Text(text, style: style.bodyMedium),
            ),
          ),
        ],
      ),
    );
  }
}

/// Which folder to share, when there is more than one.
class _FolderPicker extends StatelessWidget {
  const _FolderPicker({
    required this.value,
    required this.names,
    required this.onChanged,
  });

  final String? value;
  final List<String> names;
  final ValueChanged<String?>? onChanged;

  @override
  Widget build(BuildContext context) {
    final c = MaxColors.of(context);
    return Align(
      alignment: Alignment.centerLeft,
      child: Container(
        padding: const EdgeInsets.only(left: Space.l, right: Space.s),
        decoration: BoxDecoration(
          color: c.raised,
          border: Border.all(color: c.line),
          borderRadius: BorderRadius.circular(Radii.button),
        ),
        child: DropdownButtonHideUnderline(
          child: DropdownButton<String>(
            value: value,
            borderRadius: BorderRadius.circular(Radii.field),
            dropdownColor: c.raised,
            icon: const LineIcon(LinePaths.chevronDown, size: 20),
            items: [
              for (final n in names)
                DropdownMenuItem(value: n, child: Text('Share $n')),
            ],
            onChanged: onChanged,
          ),
        ),
      ),
    );
  }
}
