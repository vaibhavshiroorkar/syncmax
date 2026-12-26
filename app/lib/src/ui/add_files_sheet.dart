// Where files to add come from on a phone (D41): its photos, the camera
// or its files. A PC opens its one file dialog at once instead.

import 'package:material_ui/material_ui.dart';

import '../host.dart';
import 'line_icon.dart';
import 'theme.dart';

/// Ask where to pick from; null if the user closed the sheet.
Future<PickFrom?> showAddFiles(BuildContext context) =>
    showModalBottomSheet<PickFrom>(
      context: context,
      showDragHandle: true,
      isScrollControlled: true,
      builder: (_) => const AddFilesSheet(),
    );

class AddFilesSheet extends StatelessWidget {
  const AddFilesSheet({super.key});

  static const _choices = [
    (PickFrom.photos, LinePaths.image, 'Photos', 'From your albums'),
    (PickFrom.videos, LinePaths.video, 'Videos', 'From your albums'),
    (PickFrom.camera, LinePaths.camera, 'Take a photo', 'With the camera'),
    (PickFrom.files, LinePaths.file, 'Files', 'Any kind, from any folder'),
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
        ],
      ),
    ),
  );
}
