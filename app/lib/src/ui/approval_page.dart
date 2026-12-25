import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import '../words.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// What the mass-change guard holds back in a folder (ARCHITECTURE rule
/// 5), and the button that lets it through.
class ApprovalPage extends StatefulWidget {
  const ApprovalPage({super.key, required this.c, required this.folder});

  final AppController c;
  final FolderInfo folder;

  @override
  State<ApprovalPage> createState() => _ApprovalPageState();
}

class _ApprovalPageState extends State<ApprovalPage> {
  HeldChanges? held;
  bool loaded = false;
  bool sending = false;
  String? error;

  @override
  void initState() {
    super.initState();
    _load();
  }

  Future<void> _load() async {
    try {
      final h = await widget.c.app.heldChanges(folderId: widget.folder.id);
      if (!mounted) return;
      setState(() {
        held = h;
        loaded = true;
      });
    } catch (e) {
      if (mounted) setState(() => error = errorText(e));
    }
  }

  Future<void> _approve(HeldChanges h) async {
    final messenger = ScaffoldMessenger.of(context);
    final navigator = Navigator.of(context);
    // The number on this page: what came in since asks again.
    final seen = h.deletes + h.edits;
    setState(() => sending = true);
    try {
      final waited = await widget.c.approveHeld(widget.folder, seen);
      messenger.showSnackBar(
        SnackBar(
          content: Text(
            waited
                ? 'Letting ${countText(seen, 'change')} through'
                : 'Nothing is waiting any more',
          ),
        ),
      );
      navigator.pop();
    } catch (e) {
      if (!mounted) return;
      setState(() {
        sending = false;
        error = errorText(e);
      });
    }
  }

  @override
  Widget build(BuildContext context) {
    final h = held;
    final text = Theme.of(context).textTheme;
    return Scaffold(
      appBar: ColumnAppBar(
        title: PageTitle('Changes held back', subtitle: widget.folder.name),
      ),
      body: PageList(
        children: [
          if (error != null) ...[
            Note(danger: true, child: Text(error!)),
            const SizedBox(height: Space.l),
          ],
          if (!loaded && error == null) const LoadingBar(),
          if (loaded && h == null)
            const EmptyHint('Nothing is waiting any more.'),
          if (h != null) ...[
            Text(heldText(h), style: text.titleSmall),
            const SizedBox(height: Space.s),
            Text(
              'That is a lot at once, so Syncmax asks first. If you did not '
              'expect it, leave it and look at your other devices. Until you '
              'let it through, no changes from them come into this folder.',
              style: text.bodyMedium,
            ),
            const SizedBox(height: Space.s),
            Text(
              [
                if (h.deletes > 0)
                  'A moved or renamed file counts as deleted, and comes back '
                      'in its new place.',
                keptText(widget.folder),
              ].join(' '),
              style: text.bodySmall,
            ),
            const SizedBox(height: Space.l),
            SectionTitle('Files', count: '${h.deletes + h.edits}'),
            for (final f in h.files) _HeldRow(f),
            if (h.files.length < h.deletes + h.edits)
              Text(
                'And ${h.deletes + h.edits - h.files.length} more.',
                style: text.bodySmall,
              ),
          ],
        ],
      ),
      bottomNavigationBar: h == null
          ? null
          : ActionBar(
              children: [
                FilledButton(
                  key: const Key('approve-held'),
                  onPressed: sending ? null : () => _approve(h),
                  child: const Text('Let them through'),
                ),
                OutlinedButton(
                  key: const Key('leave-held'),
                  onPressed: () => Navigator.pop(context),
                  child: const Text('Not now'),
                ),
              ],
            ),
    );
  }
}

class _HeldRow extends StatelessWidget {
  const _HeldRow(this.f);

  final HeldFile f;

  @override
  Widget build(BuildContext context) => Padding(
    padding: const EdgeInsets.symmetric(vertical: Space.s),
    child: Row(
      crossAxisAlignment: CrossAxisAlignment.start,
      children: [
        Expanded(
          child: FileHeading(
            f.path,
            icon: f.deleted ? LinePaths.close : LinePaths.file,
          ),
        ),
        const SizedBox(width: Space.m),
        Text(
          f.deleted ? 'Delete' : 'Replace',
          style: Theme.of(context).textTheme.bodySmall,
        ),
      ],
    ),
  );
}
