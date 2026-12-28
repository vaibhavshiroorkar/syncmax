import 'package:material_ui/material_ui.dart';

import '../controller.dart';
import '../rust/api/app.dart';
import 'line_icon.dart';
import 'parts.dart';
import 'theme.dart';

/// How many shared file names the page lists before "and N more".
const shownShares = 5;

/// The folder a share goes into without asking (D44): the only one there
/// is, if it sends what is added here. Null means ask.
FolderInfo? onlyFolder(AppController c) {
  final folders = c.isSetUp ? c.folders : const <FolderInfo>[];
  return folders.length == 1 && _sends(folders.single) ? folders.single : null;
}

/// Files added to a Receive only folder would never be sent.
bool _sends(FolderInfo f) => f.direction != SyncDirection.receiveOnly;

/// Files shared to Syncmax from the gallery or another app (D35): pick
/// the folder they go in. They are copied into the folder's top, as Add
/// files does (D34). Leaving without a choice drops the share.
class SharePage extends StatefulWidget {
  const SharePage({
    super.key,
    required this.c,
    required this.names,
    this.error,
  });

  final AppController c;

  /// The shared files' names, as the sending app gives them.
  final List<String> names;

  /// Why saving them without asking failed.
  final String? error;

  @override
  State<SharePage> createState() => _SharePageState();
}

class _SharePageState extends State<SharePage> {
  bool saving = false;
  bool saved = false;
  late String? error = widget.error;

  @override
  void dispose() {
    // Back without a choice: Android keeps nothing for later.
    if (!saved) widget.c.host.dropShared();
    super.dispose();
  }

  Future<void> _save(FolderInfo f) async {
    final nav = Navigator.of(context);
    final messenger = ScaffoldMessenger.of(context);
    setState(() {
      saving = true;
      error = null;
    });
    try {
      final line = await widget.c.saveShared(f);
      saved = true;
      // Back during a long copy closed this page already; a pop now would
      // close the one below it.
      if (mounted) nav.pop();
      messenger.showSnackBar(SnackBar(content: Text(line)));
    } catch (e) {
      if (mounted) setState(() => error = errorText(e));
    } finally {
      if (mounted) setState(() => saving = false);
    }
  }

  @override
  Widget build(BuildContext context) {
    final n = widget.names.length;
    final c = widget.c;
    final folders = c.isSetUp ? c.folders : const <FolderInfo>[];
    final more = n - shownShares;
    return Scaffold(
      appBar: ColumnAppBar(
        title: PageTitle(
          'Save to Syncmax',
          subtitle: n == 1 ? '1 file' : '$n files',
        ),
      ),
      body: PageList(
        children: [
          if (saving) const LoadingBar(),
          if (error != null)
            Padding(
              padding: const EdgeInsets.only(bottom: Space.l),
              child: Note(
                key: const Key('share-error'),
                danger: true,
                child: Text(error!),
              ),
            ),
          const SectionTitle('Choose a folder'),
          if (folders.isEmpty)
            const EmptyHint(
              'Add a folder in Syncmax first, then share the files again.',
            )
          else
            Card(
              child: Column(
                children: [
                  for (final f in folders)
                    _FolderRow(f: f, onTap: saving ? null : () => _save(f)),
                ],
              ),
            ),
          const SizedBox(height: Space.l),
          SectionTitle('Files', count: '$n'),
          Card(
            child: Column(
              children: [
                for (final name in widget.names.take(shownShares))
                  ListTile(
                    leading: const LineIcon(LinePaths.file, size: 20),
                    title: Text(name, overflow: TextOverflow.ellipsis),
                  ),
                if (more > 0) ListTile(title: Text('and $more more')),
              ],
            ),
          ),
        ],
      ),
    );
  }
}

class _FolderRow extends StatelessWidget {
  const _FolderRow({required this.f, required this.onTap});

  final FolderInfo f;
  final VoidCallback? onTap;

  @override
  Widget build(BuildContext context) {
    final receiving = !_sends(f);
    return ListTile(
      key: Key('share-to-${f.id}'),
      leading: const LineIcon(LinePaths.folder, size: 20),
      title: Text(f.name),
      subtitle: Text(
        receiving
            ? 'Receive only on this phone, so files added here are not sent'
            : 'Goes in the top of the folder',
      ),
      enabled: onTap != null && !receiving,
      onTap: onTap,
    );
  }
}
