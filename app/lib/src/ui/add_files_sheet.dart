// Where files to add come from on a phone (D41, D43): the camera,
// the gallery or the file picker, or a new folder (D52). A PC opens its one file dialog at once instead.

import 'package:material_ui/material_ui.dart';

import '../host.dart';
import 'line_icon.dart';
import 'theme.dart';

/// Ask where to pick from; null if the user closed the sheet or chose
/// [onNewFolder].
Future<PickFrom?> showAddFiles(
  BuildContext context, {
  required VoidCallback onNewFolder,
}) => showModalBottomSheet<PickFrom>(
  context: context,
  showDragHandle: true,
  isScrollControlled: true,
  builder: (_) => AddFilesSheet(onNewFolder: onNewFolder),
);

class AddFilesSheet extends StatelessWidget {
  const AddFilesSheet({super.key, required this.onNewFolder});

  final VoidCallback onNewFolder;

  static const _choices = [
    (PickFrom.camera, LinePaths.camera, 'Camera', 'Take a photo'),
    (PickFrom.gallery, LinePaths.image, 'Gallery', 'Photos and videos'),
    (PickFrom.files, LinePaths.file, 'Files', 'Any kind of file'),
  ];

  @override
  Widget build(BuildContext context) => SafeArea(
    child: SingleChildScrollView(
      padding: const EdgeInsets.only(bottom: Space.l),
      child: Column(
        crossAxisAlignment: CrossAxisAlignment.start,
        mainAxisSize: MainAxisSize.min,
        children: [
          Padding(
            padding: const EdgeInsets.fromLTRB(Space.xl, 0, Space.xl, Space.s),
            child: Text(
              'Add to this folder',
              style: Theme.of(context).textTheme.titleMedium,
            ),
          ),
          for (final (from, icon, name, hint) in _choices)
            ListTile(
              key: Key('add-from-${from.name}'),
              contentPadding: const EdgeInsets.symmetric(horizontal: Space.xl),
              leading: LineIcon(icon, size: 24),
              title: Text(name),
              subtitle: Text(hint),
              onTap: () => Navigator.pop(context, from),
            ),
          ListTile(
            key: const Key('add-new-folder'),
            contentPadding: const EdgeInsets.symmetric(horizontal: Space.xl),
            leading: const LineIcon(LinePaths.folderPlus, size: 24),
            title: const Text('New folder'),
            subtitle: const Text('Make a folder in this one'),
            onTap: () {
              Navigator.pop(context);
              onNewFolder();
            },
          ),
        ],
      ),
    ),
  );
}
